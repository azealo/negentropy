export type DistroBase = 'debian' | 'ubuntu' | 'fedora' | 'almalinux' | 'rockylinux';
export type KairosVariant = 'core' | 'standard';
export type ImageBuildStatus =
  | 'pending'
  | 'building_container'
  | 'extracting_netboot'
  | 'ready'
  | 'failed';
export type BootMode = 'install' | 'live';
export type NodeBootStage =
  | 'discovered'
  | 'ipxe_chainloaded'
  | 'script_served'
  | 'fetching_artifacts'
  | 'cloud_config_served'
  | 'ready';

export interface CreateKairosImageRequest {
  name: string;
  distro: DistroBase;
  base_image: string | null;
  variant: KairosVariant;
  k3s_version: string | null;
  packages: string[];
  extra_containerfile_lines: string | null;
}

export interface KairosImage {
  id: string;
  name: string;
  distro: DistroBase;
  base_image: string;
  variant: KairosVariant;
  packages: string[];
  extra_containerfile_lines: string | null;
  status: ImageBuildStatus;
  error_message: string | null;
  oci_ref: string;
  artifact_dir: string;
  kernel_path: string | null;
  initrd_path: string | null;
  squashfs_path: string | null;
  kernel_sha256: string | null;
  initrd_sha256: string | null;
  squashfs_sha256: string | null;
  created_at: string;
  updated_at: string;
}

export interface DeploymentProfile {
  id: string;
  name: string;
  image_id: string;
  boot_mode: BootMode;
  cloud_config_yaml: string;
  extra_kernel_cmdline: string | null;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface UpsertProfileRequest {
  id: string | null;
  name: string;
  image_id: string;
  boot_mode: BootMode;
  cloud_config_yaml: string;
  extra_kernel_cmdline: string | null;
  is_default: boolean;
}

export interface FleetNode {
  mac_address: string;
  hostname: string | null;
  arch: string;
  last_ip: string | null;
  assigned_profile_id: string | null;
  boot_stage: NodeBootStage;
  last_seen_at: string;
}

export interface ApplianceSettings {
  bind_ip: string;
  advertise_ip: string;
  proxy_dhcp_port: number;
  proxy_dhcp_binl_port: number;
  tftp_port: number;
  http_port: number;
  https_port: number;
  enable_tls: boolean;
  prefer_caddy: boolean;
  caddy_admin_port: number;
  container_socket_path: string;
  data_dir: string;
  ipxe_assets_dir: string;
}

export interface NetworkInterfaceInfo {
  name: string;
  ip: string;
  is_loopback: boolean;
}

export interface ContainerRuntimeStatus {
  connected: boolean;
  socket_path: string;
  version: string | null;
  os_type: string | null;
  error: string | null;
}

export interface ApplianceStatusResponse {
  running: boolean;
  http_mode: string | null;
  bound_dhcp_port: number | null;
  bound_binl_port: number | null;
  bound_tftp_port: number | null;
  bound_http_port: number | null;
  bound_https_port: number | null;
  caddy_binary_found: boolean;
  container_runtime: ContainerRuntimeStatus;
  interfaces: NetworkInterfaceInfo[];
}

export type TelemetryEvent =
  | {
      kind: 'build_log';
      image_id: string;
      stream: string;
      line: string;
      timestamp: string;
    }
  | {
      kind: 'image_status_changed';
      image_id: string;
      status: ImageBuildStatus;
      error: string | null;
      timestamp: string;
    }
  | {
      kind: 'pxe_packet';
      source_ip: string;
      mac_address: string;
      arch: string;
      message_type: string;
      action: string;
      timestamp: string;
    }
  | {
      kind: 'tftp_transfer';
      peer: string;
      filename: string;
      bytes_sent: number;
      completed: boolean;
      timestamp: string;
    }
  | {
      kind: 'http_boot_request';
      peer: string;
      path: string;
      status: number;
      detail: string;
      timestamp: string;
    }
  | {
      kind: 'sidecar_log';
      source: string;
      level: string;
      line: string;
      timestamp: string;
    };
