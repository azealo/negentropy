//! Embedded SQLite persistence layer using sqlx.

use std::path::Path;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use negentropy_core::{
    ApplianceSettings, BootMode, CreateKairosImageRequest, DeploymentProfile, DistroBase,
    FleetNode, ImageBuildStatus, KairosImage, KairosVariant, NegentropyError, NodeBootStage,
    UpsertProfileRequest, normalize_mac,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

/// Handle to the SQLite connection pool and repositories.
#[derive(Debug, Clone)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    /// Opens or creates the SQLite database at `db_path` (or `:memory:` for tests) and runs migrations.
    pub async fn connect(db_path: &str) -> Result<Self, NegentropyError> {
        if db_path != ":memory:" {
            if let Some(parent) = Path::new(db_path).parent() {
                if !parent.as_os_str().is_empty() {
                    tokio::fs::create_dir_all(parent).await?;
                }
            }
        }

        let url = if db_path == ":memory:" {
            "sqlite::memory:".to_string()
        } else {
            format!("sqlite://{db_path}")
        };

        let opts = SqliteConnectOptions::from_str(&url)
            .map_err(|e| NegentropyError::Database(e.to_string()))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .map_err(|e| NegentropyError::Database(e.to_string()))?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .map_err(|e| NegentropyError::Database(format!("migration failed: {e}")))?;

        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Loads saved appliance settings or returns defaults if none are persisted yet.
    pub async fn get_settings(&self) -> Result<ApplianceSettings, NegentropyError> {
        let row = sqlx::query("SELECT value_json FROM settings WHERE key = 'appliance_settings'")
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;

        match row {
            Some(r) => {
                let raw: String = r.get("value_json");
                serde_json::from_str(&raw).map_err(|e| NegentropyError::Database(e.to_string()))
            }
            None => Ok(ApplianceSettings::default()),
        }
    }

    /// Persists appliance settings.
    pub async fn save_settings(&self, settings: &ApplianceSettings) -> Result<(), NegentropyError> {
        let value_json =
            serde_json::to_string(settings).map_err(|e| NegentropyError::Database(e.to_string()))?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('appliance_settings', ?, ?)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        )
        .bind(value_json)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    /// Inserts a new pending Kairos image build record.
    pub async fn create_image(
        &self,
        req: &CreateKairosImageRequest,
        data_dir: &str,
    ) -> Result<KairosImage, NegentropyError> {
        let name = req.name.trim();
        if name.is_empty() {
            return Err(NegentropyError::Validation(
                "image name cannot be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let base_image = req
            .base_image
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| req.distro.default_image_tag())
            .to_string();
        let slug: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let oci_ref = format!("localhost/negentropy/kairos-{slug}:{}", &id[..8]);
        let artifact_dir = format!("{}/artifacts/{id}", data_dir.trim_end_matches('/'));
        let packages_json = serde_json::to_string(&req.packages)
            .map_err(|e| NegentropyError::Database(e.to_string()))?;

        sqlx::query(
            "INSERT INTO images (
                id, name, distro, base_image, variant, packages_json, extra_containerfile_lines,
                status, oci_ref, artifact_dir, created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(name)
        .bind(req.distro.as_str())
        .bind(&base_image)
        .bind(req.variant.as_str())
        .bind(&packages_json)
        .bind(&req.extra_containerfile_lines)
        .bind(ImageBuildStatus::Pending.as_str())
        .bind(&oci_ref)
        .bind(&artifact_dir)
        .bind(now.to_rfc3339())
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(db_err)?;

        self.get_image(&id)
            .await?
            .ok_or_else(|| NegentropyError::Database("inserted image missing".to_string()))
    }

    pub async fn update_image_status(
        &self,
        id: &str,
        status: ImageBuildStatus,
        error_message: Option<&str>,
    ) -> Result<(), NegentropyError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE images SET status = ?, error_message = ?, updated_at = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(error_message)
            .bind(now)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn set_image_artifacts(
        &self,
        id: &str,
        kernel_path: &str,
        initrd_path: &str,
        squashfs_path: &str,
        kernel_sha256: &str,
        initrd_sha256: &str,
        squashfs_sha256: &str,
    ) -> Result<(), NegentropyError> {
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE images SET
                status = 'ready',
                error_message = NULL,
                kernel_path = ?,
                initrd_path = ?,
                squashfs_path = ?,
                kernel_sha256 = ?,
                initrd_sha256 = ?,
                squashfs_sha256 = ?,
                updated_at = ?
             WHERE id = ?",
        )
        .bind(kernel_path)
        .bind(initrd_path)
        .bind(squashfs_path)
        .bind(kernel_sha256)
        .bind(initrd_sha256)
        .bind(squashfs_sha256)
        .bind(now)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn get_image(&self, id: &str) -> Result<Option<KairosImage>, NegentropyError> {
        let row = sqlx::query("SELECT * FROM images WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        row.map(row_to_image).transpose()
    }

    pub async fn list_images(&self) -> Result<Vec<KairosImage>, NegentropyError> {
        let rows = sqlx::query("SELECT * FROM images ORDER BY created_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.into_iter().map(row_to_image).collect()
    }

    pub async fn delete_image(&self, id: &str) -> Result<(), NegentropyError> {
        sqlx::query("DELETE FROM images WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Creates or updates a deployment profile; enforces a single default profile when `is_default` is true.
    pub async fn upsert_profile(
        &self,
        req: &UpsertProfileRequest,
    ) -> Result<DeploymentProfile, NegentropyError> {
        if req.name.trim().is_empty() {
            return Err(NegentropyError::Validation(
                "profile name cannot be empty".to_string(),
            ));
        }
        if self.get_image(&req.image_id).await?.is_none() {
            return Err(NegentropyError::NotFound(format!(
                "image {} not found",
                req.image_id
            )));
        }

        let mut tx = self.pool.begin().await.map_err(db_err)?;
        if req.is_default {
            sqlx::query("UPDATE profiles SET is_default = 0")
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
        }

        let id = req
            .id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            "INSERT INTO profiles (id, name, image_id, boot_mode, cloud_config_yaml, extra_kernel_cmdline, is_default, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                image_id = excluded.image_id,
                boot_mode = excluded.boot_mode,
                cloud_config_yaml = excluded.cloud_config_yaml,
                extra_kernel_cmdline = excluded.extra_kernel_cmdline,
                is_default = excluded.is_default,
                updated_at = excluded.updated_at",
        )
        .bind(&id)
        .bind(req.name.trim())
        .bind(&req.image_id)
        .bind(req.boot_mode.as_str())
        .bind(&req.cloud_config_yaml)
        .bind(&req.extra_kernel_cmdline)
        .bind(if req.is_default { 1_i64 } else { 0_i64 })
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        tx.commit().await.map_err(db_err)?;
        self.get_profile(&id)
            .await?
            .ok_or_else(|| NegentropyError::Database("upserted profile missing".to_string()))
    }

    pub async fn set_default_profile(&self, id: &str) -> Result<(), NegentropyError> {
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        sqlx::query("UPDATE profiles SET is_default = 0")
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        let res = sqlx::query("UPDATE profiles SET is_default = 1, updated_at = ? WHERE id = ?")
            .bind(Utc::now().to_rfc3339())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db_err)?;
        if res.rows_affected() == 0 {
            return Err(NegentropyError::NotFound(format!("profile {id} not found")));
        }
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    pub async fn get_profile(&self, id: &str) -> Result<Option<DeploymentProfile>, NegentropyError> {
        let row = sqlx::query("SELECT * FROM profiles WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        row.map(row_to_profile).transpose()
    }

    pub async fn get_default_profile(&self) -> Result<Option<DeploymentProfile>, NegentropyError> {
        let row = sqlx::query(
            "SELECT * FROM profiles ORDER BY is_default DESC, updated_at DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(db_err)?;
        row.map(row_to_profile).transpose()
    }

    pub async fn list_profiles(&self) -> Result<Vec<DeploymentProfile>, NegentropyError> {
        let rows = sqlx::query("SELECT * FROM profiles ORDER BY is_default DESC, created_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.into_iter().map(row_to_profile).collect()
    }

    pub async fn delete_profile(&self, id: &str) -> Result<(), NegentropyError> {
        sqlx::query("DELETE FROM profiles WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    /// Resolves the deployment profile for a client MAC (assigned profile first, else default profile).
    pub async fn resolve_profile_for_mac(
        &self,
        mac: Option<&str>,
    ) -> Result<Option<DeploymentProfile>, NegentropyError> {
        if let Some(raw_mac) = mac {
            let norm = normalize_mac(raw_mac);
            let row = sqlx::query("SELECT assigned_profile_id FROM nodes WHERE mac_address = ?")
                .bind(norm)
                .fetch_optional(&self.pool)
                .await
                .map_err(db_err)?;
            if let Some(r) = row {
                let assigned: Option<String> = r.get("assigned_profile_id");
                if let Some(profile_id) = assigned {
                    if let Some(profile) = self.get_profile(&profile_id).await? {
                        return Ok(Some(profile));
                    }
                }
            }
        }
        self.get_default_profile().await
    }

    /// Records or updates telemetry for a PXE client node.
    pub async fn record_node_seen(
        &self,
        mac: &str,
        arch: &str,
        last_ip: Option<&str>,
        stage: NodeBootStage,
    ) -> Result<FleetNode, NegentropyError> {
        let norm_mac = normalize_mac(mac);
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO nodes (mac_address, arch, last_ip, boot_stage, last_seen_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(mac_address) DO UPDATE SET
                arch = excluded.arch,
                last_ip = COALESCE(excluded.last_ip, nodes.last_ip),
                boot_stage = excluded.boot_stage,
                last_seen_at = excluded.last_seen_at",
        )
        .bind(&norm_mac)
        .bind(arch)
        .bind(last_ip)
        .bind(stage.as_str())
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;

        let row = sqlx::query("SELECT * FROM nodes WHERE mac_address = ?")
            .bind(&norm_mac)
            .fetch_one(&self.pool)
            .await
            .map_err(db_err)?;
        row_to_node(row)
    }

    pub async fn assign_node_profile(
        &self,
        mac: &str,
        profile_id: Option<&str>,
    ) -> Result<(), NegentropyError> {
        let norm_mac = normalize_mac(mac);
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "INSERT INTO nodes (mac_address, arch, assigned_profile_id, boot_stage, last_seen_at)
             VALUES (?, 'unknown', ?, 'discovered', ?)
             ON CONFLICT(mac_address) DO UPDATE SET assigned_profile_id = excluded.assigned_profile_id",
        )
        .bind(norm_mac)
        .bind(profile_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }

    pub async fn list_nodes(&self) -> Result<Vec<FleetNode>, NegentropyError> {
        let rows = sqlx::query("SELECT * FROM nodes ORDER BY last_seen_at DESC")
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.into_iter().map(row_to_node).collect()
    }
}

fn db_err(e: sqlx::Error) -> NegentropyError {
    NegentropyError::Database(e.to_string())
}

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn row_to_image(r: sqlx::sqlite::SqliteRow) -> Result<KairosImage, NegentropyError> {
    let distro_s: String = r.get("distro");
    let variant_s: String = r.get("variant");
    let pkgs_s: String = r.get("packages_json");
    let status_s: String = r.get("status");
    let created_s: String = r.get("created_at");
    let updated_s: String = r.get("updated_at");

    Ok(KairosImage {
        id: r.get("id"),
        name: r.get("name"),
        distro: DistroBase::parse(&distro_s)?,
        base_image: r.get("base_image"),
        variant: KairosVariant::parse(&variant_s)?,
        packages: serde_json::from_str(&pkgs_s).unwrap_or_default(),
        extra_containerfile_lines: r.get("extra_containerfile_lines"),
        status: ImageBuildStatus::parse(&status_s),
        error_message: r.get("error_message"),
        oci_ref: r.get("oci_ref"),
        artifact_dir: r.get("artifact_dir"),
        kernel_path: r.get("kernel_path"),
        initrd_path: r.get("initrd_path"),
        squashfs_path: r.get("squashfs_path"),
        kernel_sha256: r.get("kernel_sha256"),
        initrd_sha256: r.get("initrd_sha256"),
        squashfs_sha256: r.get("squashfs_sha256"),
        created_at: parse_dt(&created_s),
        updated_at: parse_dt(&updated_s),
    })
}

fn row_to_profile(r: sqlx::sqlite::SqliteRow) -> Result<DeploymentProfile, NegentropyError> {
    let boot_mode_s: String = r.get("boot_mode");
    let is_def: i64 = r.get("is_default");
    let created_s: String = r.get("created_at");
    let updated_s: String = r.get("updated_at");
    Ok(DeploymentProfile {
        id: r.get("id"),
        name: r.get("name"),
        image_id: r.get("image_id"),
        boot_mode: BootMode::parse(&boot_mode_s)?,
        cloud_config_yaml: r.get("cloud_config_yaml"),
        extra_kernel_cmdline: r.get("extra_kernel_cmdline"),
        is_default: is_def != 0,
        created_at: parse_dt(&created_s),
        updated_at: parse_dt(&updated_s),
    })
}

fn row_to_node(r: sqlx::sqlite::SqliteRow) -> Result<FleetNode, NegentropyError> {
    let stage_s: String = r.get("boot_stage");
    let seen_s: String = r.get("last_seen_at");
    Ok(FleetNode {
        mac_address: r.get("mac_address"),
        hostname: r.get("hostname"),
        arch: r.get("arch"),
        last_ip: r.get("last_ip"),
        assigned_profile_id: r.get("assigned_profile_id"),
        boot_stage: NodeBootStage::parse(&stage_s),
        last_seen_at: parse_dt(&seen_s),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn database_crud_and_mac_resolution() {
        let db = Database::connect(":memory:").await.expect("connect");

        let img = db
            .create_image(
                &CreateKairosImageRequest {
                    name: "Debian Workstation".to_string(),
                    distro: DistroBase::Debian,
                    base_image: None,
                    variant: KairosVariant::Core,
                    k3s_version: None,
                    packages: vec!["curl".to_string(), "vim".to_string()],
                    extra_containerfile_lines: None,
                },
                "/tmp/negentropy",
            )
            .await
            .expect("create image");

        assert_eq!(img.distro, DistroBase::Debian);
        assert_eq!(img.base_image, "debian:12");

        let profile = db
            .upsert_profile(&UpsertProfileRequest {
                id: None,
                name: "Default Debian".to_string(),
                image_id: img.id.clone(),
                boot_mode: BootMode::Install,
                cloud_config_yaml: "#cloud-config\nhostname: node-01\n".to_string(),
                extra_kernel_cmdline: None,
                is_default: true,
            })
            .await
            .expect("upsert profile");

        db.record_node_seen(
            "AA-BB-CC-DD-EE-FF",
            "x86_64-efi",
            Some("192.168.1.50"),
            NodeBootStage::Discovered,
        )
        .await
        .expect("record node");

        let resolved = db
            .resolve_profile_for_mac(Some("aa:bb:cc:dd:ee:ff"))
            .await
            .expect("resolve");
        assert_eq!(resolved.map(|p| p.id), Some(profile.id));
    }
}
