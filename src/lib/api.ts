import { Channel, invoke } from '@tauri-apps/api/core';
import type {
  ApplianceSettings,
  ApplianceStatusResponse,
  CreateKairosImageRequest,
  DeploymentProfile,
  FleetNode,
  KairosImage,
  TelemetryEvent,
  UpsertProfileRequest
} from './types';

export function isTauriEnv(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function getSystemStatus(): Promise<ApplianceStatusResponse> {
  return invoke<ApplianceStatusResponse>('get_system_status');
}

export async function subscribeTelemetry(
  onEvent: (event: TelemetryEvent) => void
): Promise<void> {
  const channel = new Channel<TelemetryEvent>();
  channel.onmessage = onEvent;
  await invoke('subscribe_telemetry', { onEvent: channel });
}

export async function getSettings(): Promise<ApplianceSettings> {
  return invoke<ApplianceSettings>('get_settings');
}

export async function updateSettings(settings: ApplianceSettings): Promise<ApplianceSettings> {
  return invoke<ApplianceSettings>('update_settings', { settings });
}

export async function startAppliance(): Promise<ApplianceStatusResponse> {
  return invoke<ApplianceStatusResponse>('start_appliance');
}

export async function stopAppliance(): Promise<ApplianceStatusResponse> {
  return invoke<ApplianceStatusResponse>('stop_appliance');
}

export async function listImages(): Promise<KairosImage[]> {
  return invoke<KairosImage[]>('list_images');
}

export async function previewContainerfile(req: CreateKairosImageRequest): Promise<string> {
  return invoke<string>('preview_containerfile', { req });
}

export async function startKairosBuild(req: CreateKairosImageRequest): Promise<KairosImage> {
  return invoke<KairosImage>('start_kairos_build', { req });
}

export async function deleteImage(id: string): Promise<void> {
  await invoke('delete_image', { id });
}

export async function listProfiles(): Promise<DeploymentProfile[]> {
  return invoke<DeploymentProfile[]>('list_profiles');
}

export async function defaultCloudConfig(hostname: string): Promise<string> {
  return invoke<string>('default_cloud_config', { hostname });
}

export async function upsertProfile(req: UpsertProfileRequest): Promise<DeploymentProfile> {
  return invoke<DeploymentProfile>('upsert_profile', { req });
}

export async function setDefaultProfile(id: string): Promise<void> {
  await invoke('set_default_profile', { id });
}

export async function deleteProfile(id: string): Promise<void> {
  await invoke('delete_profile', { id });
}

export async function listNodes(): Promise<FleetNode[]> {
  return invoke<FleetNode[]>('list_nodes');
}

export async function assignNodeProfile(
  macAddress: string,
  profileId: string | null
): Promise<void> {
  await invoke('assign_node_profile', { macAddress, profileId });
}
