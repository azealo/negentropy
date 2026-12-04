//! Shared domain models, configuration types, errors, and telemetry events for Negentropy.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Supported Linux base distributions for Kairos OS image builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DistroBase {
    Debian,
    Ubuntu,
    Fedora,
    AlmaLinux,
    RockyLinux,
}

impl DistroBase {
    /// Returns the default container base image tag for the distribution.
    pub fn default_image_tag(self) -> &'static str {
        match self {
            Self::Debian => "debian:12",
            Self::Ubuntu => "ubuntu:24.04",
            Self::Fedora => "fedora:41",
            Self::AlmaLinux => "almalinux:9",
            Self::RockyLinux => "rockylinux:9",
        }
    }

    /// Returns the canonical lowercase identifier stored in SQLite.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Debian => "debian",
            Self::Ubuntu => "ubuntu",
            Self::Fedora => "fedora",
            Self::AlmaLinux => "almalinux",
            Self::RockyLinux => "rockylinux",
        }
    }

    /// Parses a stored distribution identifier.
    pub fn parse(s: &str) -> Result<Self, NegentropyError> {
        match s.to_ascii_lowercase().as_str() {
            "debian" => Ok(Self::Debian),
            "ubuntu" => Ok(Self::Ubuntu),
            "fedora" => Ok(Self::Fedora),
            "almalinux" | "alma" => Ok(Self::AlmaLinux),
            "rockylinux" | "rocky" => Ok(Self::RockyLinux),
            other => Err(NegentropyError::Validation(format!(
                "unsupported base distribution: {other}"
            ))),
        }
    }
}

/// Kairos build variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum KairosVariant {
    #[default]
    Core,
    Standard,
}

impl KairosVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Standard => "standard",
        }
    }

    pub fn parse(s: &str) -> Result<Self, NegentropyError> {
        match s.to_ascii_lowercase().as_str() {
            "core" => Ok(Self::Core),
            "standard" => Ok(Self::Standard),
            other => Err(NegentropyError::Validation(format!(
                "unsupported Kairos variant: {other}"
            ))),
        }
    }
}

/// Lifecycle state of a Kairos image build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageBuildStatus {
    Pending,
    BuildingContainer,
    ExtractingNetboot,
    Ready,
    Failed,
}

impl ImageBuildStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::BuildingContainer => "building_container",
            Self::ExtractingNetboot => "extracting_netboot",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "building_container" => Self::BuildingContainer,
            "extracting_netboot" => Self::ExtractingNetboot,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

/// Input specification to build a custom Kairos Linux image.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateKairosImageRequest {
    pub name: String,
    pub distro: DistroBase,
    pub base_image: Option<String>,
    pub variant: KairosVariant,
    pub k3s_version: Option<String>,
    pub packages: Vec<String>,
    pub extra_containerfile_lines: Option<String>,
}

/// Persisted Kairos image metadata and netboot artifact locations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KairosImage {
    pub id: String,
    pub name: String,
    pub distro: DistroBase,
    pub base_image: String,
    pub variant: KairosVariant,
    pub packages: Vec<String>,
    pub extra_containerfile_lines: Option<String>,
    pub status: ImageBuildStatus,
    pub error_message: Option<String>,
    pub oci_ref: String,
    pub artifact_dir: String,
    pub kernel_path: Option<String>,
    pub initrd_path: Option<String>,
    pub squashfs_path: Option<String>,
    pub kernel_sha256: Option<String>,
    pub initrd_sha256: Option<String>,
    pub squashfs_sha256: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Boot behavior when a client fetches the Kairos iPXE entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BootMode {
    #[default]
    Install,
    Live,
}

impl BootMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Live => "live",
        }
    }

    pub fn parse(s: &str) -> Result<Self, NegentropyError> {
        match s.to_ascii_lowercase().as_str() {
            "install" => Ok(Self::Install),
            "live" => Ok(Self::Live),
            other => Err(NegentropyError::Validation(format!(
                "unsupported boot mode: {other}"
            ))),
        }
    }
}

/// Declarative deployment profile binding an image, boot mode, and Kairos cloud-config.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentProfile {
    pub id: String,
    pub name: String,
    pub image_id: String,
    pub boot_mode: BootMode,
    pub cloud_config_yaml: String,
    pub extra_kernel_cmdline: Option<String>,
    pub is_default: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Payload for creating or updating a deployment profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertProfileRequest {
    pub id: Option<String>,
    pub name: String,
    pub image_id: String,
    pub boot_mode: BootMode,
    pub cloud_config_yaml: String,
    pub extra_kernel_cmdline: Option<String>,
    pub is_default: bool,
}

/// PXE boot progression state observed for a client MAC address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NodeBootStage {
    #[default]
    Discovered,
    IpxeChainloaded,
    ScriptServed,
    FetchingArtifacts,
    CloudConfigServed,
    Ready,
}

impl NodeBootStage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Discovered => "discovered",
            Self::IpxeChainloaded => "ipxe_chainloaded",
            Self::ScriptServed => "script_served",
            Self::FetchingArtifacts => "fetching_artifacts",
            Self::CloudConfigServed => "cloud_config_served",
            Self::Ready => "ready",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "ipxe_chainloaded" => Self::IpxeChainloaded,
            "script_served" => Self::ScriptServed,
            "fetching_artifacts" => Self::FetchingArtifacts,
            "cloud_config_served" => Self::CloudConfigServed,
            "ready" => Self::Ready,
            _ => Self::Discovered,
        }
    }
}

/// Target endpoint discovered on the LAN via ProxyDHCP/iPXE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetNode {
    pub mac_address: String,
    pub hostname: Option<String>,
    pub arch: String,
    pub last_ip: Option<String>,
    pub assigned_profile_id: Option<String>,
    pub boot_stage: NodeBootStage,
    pub last_seen_at: DateTime<Utc>,
}

/// Network and sidecar configuration for the local appliance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplianceSettings {
    pub bind_ip: String,
    pub advertise_ip: String,
    pub proxy_dhcp_port: u16,
    pub proxy_dhcp_binl_port: u16,
    pub tftp_port: u16,
    pub http_port: u16,
    pub https_port: u16,
    pub enable_tls: bool,
    pub prefer_caddy: bool,
    pub caddy_admin_port: u16,
    pub container_socket_path: String,
    pub data_dir: String,
    pub ipxe_assets_dir: String,
}

impl Default for ApplianceSettings {
    fn default() -> Self {
        let default_ip = detect_primary_ipv4().unwrap_or_else(|| "127.0.0.1".to_string());
        let socket_path = detect_container_socket();
        let data_dir = std::env::var("NEGENTROPY_DATA_DIR")
            .unwrap_or_else(|_| "./.negentropy".to_string());
        let ipxe_assets_dir = std::env::var("NEGENTROPY_IPXE_DIR")
            .unwrap_or_else(|_| "./assets/ipxe".to_string());

        Self {
            bind_ip: "0.0.0.0".to_string(),
            advertise_ip: default_ip,
            proxy_dhcp_port: 67,
            proxy_dhcp_binl_port: 4011,
            tftp_port: 69,
            http_port: 8080,
            https_port: 8443,
            enable_tls: true,
            prefer_caddy: true,
            caddy_admin_port: 2019,
            container_socket_path: socket_path,
            data_dir,
            ipxe_assets_dir,
        }
    }
}

/// Structured live log / telemetry event streamed to the Svelte UI (`@xterm/xterm` & feed).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TelemetryEvent {
    BuildLog {
        image_id: String,
        stream: String,
        line: String,
        timestamp: DateTime<Utc>,
    },
    ImageStatusChanged {
        image_id: String,
        status: ImageBuildStatus,
        error: Option<String>,
        timestamp: DateTime<Utc>,
    },
    PxePacket {
        source_ip: String,
        mac_address: String,
        arch: String,
        message_type: String,
        action: String,
        timestamp: DateTime<Utc>,
    },
    TftpTransfer {
        peer: String,
        filename: String,
        bytes_sent: u64,
        completed: bool,
        timestamp: DateTime<Utc>,
    },
    HttpBootRequest {
        peer: String,
        path: String,
        status: u16,
        detail: String,
        timestamp: DateTime<Utc>,
    },
    SidecarLog {
        source: String,
        level: String,
        line: String,
        timestamp: DateTime<Utc>,
    },
}

/// Discovered host network interface candidate for PXE binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub ip: String,
    pub is_loopback: bool,
}

/// Lists IPv4 interfaces available on the local machine.
pub fn list_ipv4_interfaces() -> Vec<NetworkInterfaceInfo> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    addrs
        .into_iter()
        .filter_map(|iface| match iface.addr {
            if_addrs::IfAddr::V4(v4) => Some(NetworkInterfaceInfo {
                name: iface.name,
                ip: v4.ip.to_string(),
                is_loopback: v4.ip.is_loopback(),
            }),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect()
}

/// Returns the first non-loopback IPv4 address if present.
pub fn detect_primary_ipv4() -> Option<String> {
    list_ipv4_interfaces()
        .into_iter()
        .find(|i| !i.is_loopback)
        .map(|i| i.ip)
}

/// Auto-detects the rootless Podman, rootful Podman, or Docker socket path.
pub fn detect_container_socket() -> String {
    if let Ok(explicit) = std::env::var("DOCKER_HOST") {
        if !explicit.is_empty() {
            return explicit;
        }
    }
    if let Ok(xdg_runtime) = std::env::var("XDG_RUNTIME_DIR") {
        let rootless = format!("{xdg_runtime}/podman/podman.sock");
        if std::path::Path::new(&rootless).exists() {
            return format!("unix://{rootless}");
        }
    }
    for candidate in [
        "/run/user/1000/podman/podman.sock",
        "/run/podman/podman.sock",
        "/var/run/docker.sock",
    ] {
        if std::path::Path::new(candidate).exists() {
            return format!("unix://{candidate}");
        }
    }
    "unix:///run/user/1000/podman/podman.sock".to_string()
}

/// Normalizes a MAC address string to lowercase colon-separated format (`aa:bb:cc:dd:ee:ff`).
pub fn normalize_mac(mac: &str) -> String {
    let hex_only: String = mac
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if hex_only.len() == 12 {
        hex_only
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).unwrap_or("00"))
            .collect::<Vec<_>>()
            .join(":")
    } else {
        mac.trim().to_ascii_lowercase()
    }
}

/// Common error type across Negentropy crates.
#[derive(Debug, Error)]
pub enum NegentropyError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("network/PXE error: {0}")]
    Network(String),
    #[error("container/Kairos error: {0}")]
    Kairos(String),
    #[error("HTTP/Caddy sidecar error: {0}")]
    HttpSidecar(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
