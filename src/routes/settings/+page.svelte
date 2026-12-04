<script lang="ts">
  import { createQuery, useQueryClient } from '@tanstack/svelte-query';
  import { Save } from 'lucide-svelte';
  import { getSettings, getSystemStatus, updateSettings } from '$lib/api';
  import type { ApplianceSettings } from '$lib/types';

  const queryClient = useQueryClient();

  const settingsQuery = createQuery({
    queryKey: ['settings'],
    queryFn: getSettings
  });

  const statusQuery = createQuery({
    queryKey: ['system-status'],
    queryFn: getSystemStatus
  });

  let draft = $state<ApplianceSettings | null>(null);
  let savedMessage = $state<string | null>(null);

  $effect(() => {
    if (!draft && $settingsQuery.data) {
      draft = { ...$settingsQuery.data };
    }
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!draft) return;
    savedMessage = null;
    await updateSettings(draft);
    await queryClient.invalidateQueries({ queryKey: ['settings'] });
    await queryClient.invalidateQueries({ queryKey: ['system-status'] });
    savedMessage = 'Settings saved. Restart the PXE/HTTP engine if running to apply port changes.';
  }
</script>

<div class="space-y-6">
  <header>
    <h2 class="text-2xl font-semibold tracking-tight">Appliance Settings</h2>
    <p class="text-sm text-zinc-400">
      Configure ProxyDHCP/TFTP ports, Caddy TLS sidecar behavior, Podman socket, and iPXE binaries.
    </p>
  </header>

  {#if draft}
    <form onsubmit={save} class="max-w-3xl space-y-5 rounded-xl border border-zinc-800 bg-zinc-900/60 p-6">
      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Bind IP</span>
          <input
            bind:value={draft.bind_ip}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>

        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Advertise IP (Next-Server / HTTP Host)</span>
          <select
            bind:value={draft.advertise_ip}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          >
            {#each $statusQuery.data?.interfaces ?? [] as iface}
              <option value={iface.ip}>{iface.ip} ({iface.name})</option>
            {/each}
            {#if !($statusQuery.data?.interfaces ?? []).some((i) => i.ip === draft?.advertise_ip)}
              <option value={draft.advertise_ip}>{draft.advertise_ip}</option>
            {/if}
          </select>
        </label>
      </div>

      <div class="grid gap-4 sm:grid-cols-3">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">ProxyDHCP Port</span>
          <input
            type="number"
            bind:value={draft.proxy_dhcp_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">BINL Port (4011)</span>
          <input
            type="number"
            bind:value={draft.proxy_dhcp_binl_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">TFTP Port</span>
          <input
            type="number"
            bind:value={draft.tftp_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
      </div>

      <div class="grid gap-4 sm:grid-cols-3">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">HTTP Port</span>
          <input
            type="number"
            bind:value={draft.http_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">HTTPS Port (Caddy TLS)</span>
          <input
            type="number"
            bind:value={draft.https_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Caddy Admin Port</span>
          <input
            type="number"
            bind:value={draft.caddy_admin_port}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm"
          />
        </label>
      </div>

      <div class="flex flex-wrap gap-6 text-sm text-zinc-300">
        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draft.prefer_caddy} />
          Prefer Bundled Caddy Sidecar (Rust Axum as fallback)
        </label>
        <label class="flex items-center gap-2">
          <input type="checkbox" bind:checked={draft.enable_tls} />
          Enable Caddy Local TLS (HTTPS)
        </label>
      </div>

      <label class="block space-y-1 text-sm">
        <span class="text-zinc-300">Podman / Docker Socket Path</span>
        <input
          bind:value={draft.container_socket_path}
          class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
        />
      </label>

      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Artifacts Data Directory</span>
          <input
            bind:value={draft.data_dir}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">iPXE Assets Directory</span>
          <input
            bind:value={draft.ipxe_assets_dir}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs"
          />
        </label>
      </div>

      {#if savedMessage}
        <p class="text-xs text-emerald-400">{savedMessage}</p>
      {/if}

      <button
        type="submit"
        class="inline-flex items-center gap-2 rounded-lg bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-500"
      >
        <Save class="h-4 w-4" />
        Save Settings
      </button>
    </form>
  {/if}
</div>
