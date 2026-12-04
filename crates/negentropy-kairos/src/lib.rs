//! Programmatic Kairos OS image builder and AuroraBoot netboot extractor using `bollard`.

pub mod cloud_config;
pub mod containerfile;

use std::path::{Path, PathBuf};

use bollard::Docker;
use bollard::container::{
    Config as ContainerConfig, CreateContainerOptions, RemoveContainerOptions,
    WaitContainerOptions,
};
use bollard::image::{BuildImageOptions, CreateImageOptions};
use bollard::models::HostConfig;
use chrono::Utc;
use futures_util::StreamExt;
use negentropy_core::{
    CreateKairosImageRequest, ImageBuildStatus, KairosImage, NegentropyError, TelemetryEvent,
};
use negentropy_db::Database;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::sync::broadcast;
use tracing::{info, warn};

const AURORABOOT_IMAGE: &str = "quay.io/kairos/auroraboot:latest";

/// Health check report for the configured Podman/Docker socket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerRuntimeStatus {
    pub connected: bool,
    pub socket_path: String,
    pub version: Option<String>,
    pub os_type: Option<String>,
    pub error: Option<String>,
}

/// Connects to Podman or Docker via unix socket / TCP URI using `bollard`.
pub fn connect_runtime(socket_path: &str) -> Result<Docker, NegentropyError> {
    let trimmed = socket_path.trim();
    if let Some(unix_path) = trimmed.strip_prefix("unix://") {
        Docker::connect_with_socket(unix_path, 120, bollard::API_DEFAULT_VERSION)
            .map_err(|e| NegentropyError::Kairos(format!("socket connect failed: {e}")))
    } else if trimmed.starts_with('/') {
        Docker::connect_with_socket(trimmed, 120, bollard::API_DEFAULT_VERSION)
            .map_err(|e| NegentropyError::Kairos(format!("socket connect failed: {e}")))
    } else {
        Docker::connect_with_local_defaults()
            .map_err(|e| NegentropyError::Kairos(format!("default connect failed: {e}")))
    }
}

/// Inspects the container daemon availability and version.
pub async fn check_runtime(socket_path: &str) -> ContainerRuntimeStatus {
    match connect_runtime(socket_path) {
        Ok(docker) => match docker.version().await {
            Ok(ver) => ContainerRuntimeStatus {
                connected: true,
                socket_path: socket_path.to_string(),
                version: ver.version,
                os_type: ver.os,
                error: None,
            },
            Err(e) => ContainerRuntimeStatus {
                connected: false,
                socket_path: socket_path.to_string(),
                version: None,
                os_type: None,
                error: Some(e.to_string()),
            },
        },
        Err(e) => ContainerRuntimeStatus {
            connected: false,
            socket_path: socket_path.to_string(),
            version: None,
            os_type: None,
            error: Some(e.to_string()),
        },
    }
}

/// Orchestrates a full Kairos image build and netboot artifact extraction (`kernel`, `initrd`, `squashfs`).
pub async fn build_and_extract_kairos(
    socket_path: String,
    db: Database,
    image: KairosImage,
    req: CreateKairosImageRequest,
    events_tx: broadcast::Sender<TelemetryEvent>,
) -> Result<KairosImage, NegentropyError> {
    let image_id = image.id.clone();
    let res = run_build_pipeline(&socket_path, &db, &image, &req, &events_tx).await;
    if let Err(ref err) = res {
        let msg = err.to_string();
        let _ = db
            .update_image_status(&image_id, ImageBuildStatus::Failed, Some(&msg))
            .await;
        let _ = events_tx.send(TelemetryEvent::ImageStatusChanged {
            image_id: image_id.clone(),
            status: ImageBuildStatus::Failed,
            error: Some(msg),
            timestamp: Utc::now(),
        });
    }
    res
}

async fn run_build_pipeline(
    socket_path: &str,
    db: &Database,
    image: &KairosImage,
    req: &CreateKairosImageRequest,
    events_tx: &broadcast::Sender<TelemetryEvent>,
) -> Result<KairosImage, NegentropyError> {
    let docker = connect_runtime(socket_path)?;
    let artifact_dir = PathBuf::from(&image.artifact_dir);
    let work_dir = artifact_dir.join("work");
    let rootfs_dir = work_dir.join("rootfs");
    let iso_dir = work_dir.join("iso");
    let netboot_dir = artifact_dir.clone();

    tokio::fs::create_dir_all(&rootfs_dir).await?;
    tokio::fs::create_dir_all(&iso_dir).await?;

    // Phase A: Build custom Kairos OCI image via bollard
    set_status(db, &image.id, ImageBuildStatus::BuildingContainer, events_tx).await?;
    let containerfile = containerfile::generate_containerfile(req);
    tokio::fs::write(artifact_dir.join("Containerfile"), &containerfile).await?;

    emit_log(
        events_tx,
        &image.id,
        "build",
        format!("Building Kairos OCI image {} ({})...", image.oci_ref, image.base_image),
    );

    let tar_bytes = create_build_context_tar(&containerfile)?;
    let build_opts = BuildImageOptions {
        dockerfile: "Containerfile",
        t: image.oci_ref.as_str(),
        rm: true,
        forcerm: true,
        ..Default::default()
    };

    let mut build_stream = docker.build_image(build_opts, None, Some(tar_bytes.into()));
    while let Some(chunk) = build_stream.next().await {
        match chunk {
            Ok(info) => {
                if let Some(stream) = info.stream {
                    for line in stream.lines().filter(|l| !l.trim().is_empty()) {
                        emit_log(events_tx, &image.id, "build", line.to_string());
                    }
                }
                if let Some(err) = info.error {
                    return Err(NegentropyError::Kairos(format!("container build error: {err}")));
                }
            }
            Err(e) => {
                return Err(NegentropyError::Kairos(format!("build stream failed: {e}")));
            }
        }
    }

    // Phase B: Export container rootfs and run AuroraBoot to generate netboot artifacts
    set_status(db, &image.id, ImageBuildStatus::ExtractingNetboot, events_tx).await?;
    emit_log(
        events_tx,
        &image.id,
        "extract",
        "Exporting rootfs from built Kairos container...",
    );

    export_image_rootfs(&docker, &image.oci_ref, &rootfs_dir).await?;
    ensure_image_pulled(&docker, AURORABOOT_IMAGE, &image.id, events_tx).await?;

    let abs_work = tokio::fs::canonicalize(&work_dir).await?;
    let abs_out = tokio::fs::canonicalize(&netboot_dir).await?;

    emit_log(
        events_tx,
        &image.id,
        "auroraboot",
        "Running AuroraBoot build-iso from exported Kairos rootfs...",
    );
    run_auroraboot_step(
        &docker,
        &image.id,
        &abs_work,
        &abs_out,
        vec![
            "build-iso".to_string(),
            "--output".to_string(),
            "/work/iso".to_string(),
            "dir:///work/rootfs".to_string(),
        ],
        events_tx,
    )
    .await?;

    let iso_file = find_first_iso(&iso_dir).await.ok_or_else(|| {
        NegentropyError::Kairos("AuroraBoot did not produce an .iso artifact".to_string())
    })?;
    let iso_filename = iso_file
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| NegentropyError::Kairos("invalid ISO filename".to_string()))?;

    emit_log(
        events_tx,
        &image.id,
        "auroraboot",
        format!("Extracting kernel, initrd, and squashfs from {iso_filename}..."),
    );
    run_auroraboot_step(
        &docker,
        &image.id,
        &abs_work,
        &abs_out,
        vec![
            "netboot".to_string(),
            format!("/work/iso/{iso_filename}"),
            "/out".to_string(),
            "kairos".to_string(),
        ],
        events_tx,
    )
    .await?;

    let kernel_path = netboot_dir.join("kairos-kernel");
    let initrd_path = netboot_dir.join("kairos-initrd");
    let squashfs_path = netboot_dir.join("kairos.squashfs");

    for required in [&kernel_path, &initrd_path, &squashfs_path] {
        if !required.is_file() {
            return Err(NegentropyError::Kairos(format!(
                "missing expected netboot artifact: {}",
                required.display()
            )));
        }
    }

    let kernel_sha = sha256_file(&kernel_path).await?;
    let initrd_sha = sha256_file(&initrd_path).await?;
    let squashfs_sha = sha256_file(&squashfs_path).await?;

    // Clean intermediate work dir while preserving final netboot artifacts
    let _ = tokio::fs::remove_dir_all(&work_dir).await;

    db.set_image_artifacts(
        &image.id,
        &kernel_path.to_string_lossy(),
        &initrd_path.to_string_lossy(),
        &squashfs_path.to_string_lossy(),
        &kernel_sha,
        &initrd_sha,
        &squashfs_sha,
    )
    .await?;

    let updated = db
        .get_image(&image.id)
        .await?
        .ok_or_else(|| NegentropyError::NotFound("image disappeared after build".to_string()))?;

    let _ = events_tx.send(TelemetryEvent::ImageStatusChanged {
        image_id: image.id.clone(),
        status: ImageBuildStatus::Ready,
        error: None,
        timestamp: Utc::now(),
    });
    emit_log(
        events_tx,
        &image.id,
        "build",
        "Kairos netboot artifacts ready for iPXE deployment.",
    );

    info!(image_id = %image.id, name = %image.name, "Kairos image ready");
    Ok(updated)
}

fn create_build_context_tar(containerfile: &str) -> Result<Vec<u8>, NegentropyError> {
    let mut buf = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut buf);
        let bytes = containerfile.as_bytes();
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "Containerfile", bytes)?;
        tar.finish()?;
    }
    Ok(buf)
}

async fn export_image_rootfs(
    docker: &Docker,
    oci_ref: &str,
    dest_dir: &Path,
) -> Result<(), NegentropyError> {
    let tmp_name = format!("negentropy-export-{}", &uuid_hex()[..10]);
    let created = docker
        .create_container(
            Some(CreateContainerOptions {
                name: tmp_name.as_str(),
                platform: None,
            }),
            ContainerConfig {
                image: Some(oci_ref),
                cmd: Some(vec!["/bin/true"]),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| NegentropyError::Kairos(format!("create export container failed: {e}")))?;

    let mut export_stream = docker.export_container(&created.id);
    let tar_path = dest_dir.with_extension("rootfs.tar");
    {
        let mut file = tokio::fs::File::create(&tar_path).await?;
        use tokio::io::AsyncWriteExt;
        while let Some(chunk) = export_stream.next().await {
            let bytes =
                chunk.map_err(|e| NegentropyError::Kairos(format!("export stream failed: {e}")))?;
            file.write_all(&bytes).await?;
        }
        file.flush().await?;
    }

    let _ = docker
        .remove_container(
            &created.id,
            Some(RemoveContainerOptions {
                force: true,
                ..Default::default()
            }),
        )
        .await;

    let tar_path_clone = tar_path.clone();
    let dest_clone = dest_dir.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<(), NegentropyError> {
        let f = std::fs::File::open(&tar_path_clone)?;
        let mut archive = tar::Archive::new(f);
        archive.set_preserve_permissions(true);
        archive.unpack(&dest_clone)?;
        let _ = std::fs::remove_file(&tar_path_clone);
        Ok(())
    })
    .await
    .map_err(|e| NegentropyError::Kairos(format!("unpack join error: {e}")))??;

    Ok(())
}

async fn ensure_image_pulled(
    docker: &Docker,
    image_ref: &str,
    image_id: &str,
    events_tx: &broadcast::Sender<TelemetryEvent>,
) -> Result<(), NegentropyError> {
    if docker.inspect_image(image_ref).await.is_ok() {
        return Ok(());
    }
    emit_log(
        events_tx,
        image_id,
        "auroraboot",
        format!("Pulling {image_ref}..."),
    );
    let mut stream = docker.create_image(
        Some(CreateImageOptions {
            from_image: image_ref,
            ..Default::default()
        }),
        None,
        None,
    );
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(info) => {
                if let Some(status) = info.status {
                    emit_log(events_tx, image_id, "auroraboot", status);
                }
            }
            Err(e) => {
                warn!(error = %e, "pull warning");
                return Err(NegentropyError::Kairos(format!(
                    "failed to pull {image_ref}: {e}"
                )));
            }
        }
    }
    Ok(())
}

async fn run_auroraboot_step(
    docker: &Docker,
    image_id: &str,
    work_dir: &Path,
    out_dir: &Path,
    cmd: Vec<String>,
    events_tx: &broadcast::Sender<TelemetryEvent>,
) -> Result<(), NegentropyError> {
    let container_name = format!("negentropy-ab-{}", &uuid_hex()[..10]);
    let binds = vec![
        format!("{}:/work:Z", work_dir.display()),
        format!("{}:/out:Z", out_dir.display()),
    ];
    let cmd_refs: Vec<&str> = cmd.iter().map(String::as_str).collect();

    let created = docker
        .create_container(
            Some(CreateContainerOptions {
                name: container_name.as_str(),
                platform: None,
            }),
            ContainerConfig {
                image: Some(AURORABOOT_IMAGE),
                cmd: Some(cmd_refs),
                host_config: Some(HostConfig {
                    binds: Some(binds),
                    privileged: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| NegentropyError::Kairos(format!("create auroraboot container failed: {e}")))?;

    docker
        .start_container::<String>(&created.id, None)
        .await
        .map_err(|e| NegentropyError::Kairos(format!("start auroraboot failed: {e}")))?;

    let mut log_stream = docker.logs(
        &created.id,
        Some(bollard::container::LogsOptions::<String> {
            follow: true,
            stdout: true,
            stderr: true,
            ..Default::default()
        }),
    );

    let events_cloned = events_tx.clone();
    let img_id_owned = image_id.to_string();
    let log_task = tokio::spawn(async move {
        while let Some(Ok(out)) = log_stream.next().await {
            let text = out.to_string();
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                emit_log(&events_cloned, &img_id_owned, "auroraboot", line.to_string());
            }
        }
    });

    let mut wait_stream = docker.wait_container(
        &created.id,
        Some(WaitContainerOptions {
            condition: "not-running",
        }),
    );
    let mut exit_code: i64 = -1;
    if let Some(Ok(wait_res)) = wait_stream.next().await {
        exit_code = wait_res.status_code;
    }

    let _ = log_task.await;
    let _ = docker
        .remove_container(
            &created.id,
            Some(RemoveContainerOptions {
                force: true,
                ..Default::default()
            }),
        )
        .await;

    if exit_code != 0 {
        return Err(NegentropyError::Kairos(format!(
            "AuroraBoot exited with non-zero status {exit_code}"
        )));
    }
    Ok(())
}

async fn find_first_iso(dir: &Path) -> Option<PathBuf> {
    let mut rd = tokio::fs::read_dir(dir).await.ok()?;
    while let Ok(Some(entry)) = rd.next_entry().await {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("iso") {
            return Some(path);
        }
    }
    None
}

async fn sha256_file(path: &Path) -> Result<String, NegentropyError> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

async fn set_status(
    db: &Database,
    image_id: &str,
    status: ImageBuildStatus,
    events_tx: &broadcast::Sender<TelemetryEvent>,
) -> Result<(), NegentropyError> {
    db.update_image_status(image_id, status, None).await?;
    let _ = events_tx.send(TelemetryEvent::ImageStatusChanged {
        image_id: image_id.to_string(),
        status,
        error: None,
        timestamp: Utc::now(),
    });
    Ok(())
}

fn emit_log(
    events_tx: &broadcast::Sender<TelemetryEvent>,
    image_id: &str,
    stream: &str,
    line: impl Into<String>,
) {
    let _ = events_tx.send(TelemetryEvent::BuildLog {
        image_id: image_id.to_string(),
        stream: stream.to_string(),
        line: line.into(),
        timestamp: Utc::now(),
    });
}

fn uuid_hex() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
