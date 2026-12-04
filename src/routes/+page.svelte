<script lang="ts">
  import { createQuery, useQueryClient } from '@tanstack/svelte-query';
  import { Play, Square, Server, Container, Shield, AlertCircle } from 'lucide-svelte';
  import XtermConsole from '$lib/components/XtermConsole.svelte';
  import {
    getSystemStatus,
    listImages,
    listNodes,
    listProfiles,
    startAppliance,
    stopAppliance
  } from '$lib/api';

  const queryClient = useQueryClient();
  let actionError = $state<string | null>(null);
  let busy = $state(false);

  const statusQuery = createQuery({
    queryKey: ['system-status'],
    queryFn: getSystemStatus,
    refetchInterval: 3000
  });

  const imagesQuery = createQuery({
    queryKey: ['images'],
    queryFn: listImages,
    refetchInterval: 5000
  });

  const profilesQuery = createQuery({
    queryKey: ['profiles'],
    queryFn: listProfiles
  });

  const nodesQuery = createQuery({
    queryKey: ['nodes'],
    queryFn: listNodes,
    refetchInterval: 3000
  });

  async function toggleEngine() {
    busy = true;
    actionError = null;
    try {
      if ($statusQuery.data?.running) {
        await stopAppliance();
      } else {
        await startAppliance();
      }
      await queryClient.invalidateQueries({ queryKey: ['system-status'] });
    } catch (err) {
      actionError = String(err);
    } finally {
      busy = false;
    }
  }

  let readyImagesCount = $derived(
    ($imagesQuery.data ?? []).filter((img) => img.status === 'ready').length
  );
  let defaultProfile = $derived(
    ($profilesQuery.data ?? []).find((p) => p.is_default) ?? ($profilesQuery.data ?? [])[0]
  );
</script>

<div class="space-y-6">
  <header class="flex flex-wrap items-center justify-between gap-4">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Appliance Control</h2>
      <p class="text-sm text-zinc-400">
        Zero-touch LAN ProxyDHCP, TFTP iPXE chainloading, and Caddy TLS artifact delivery.
      </p>
    </div>

    <button
      onclick={toggleEngine}
      disabled={busy}
      class="inline-flex items-center gap-2 rounded-lg px-4 py-2.5 text-sm font-semibold transition-colors disabled:opacity-50 {$statusQuery
        .data?.running
        ? 'bg-rose-600 text-white hover:bg-rose-500'
        : 'bg-emerald-600 text-white hover:bg-emerald-500'}"
    >
      {#if $statusQuery.data?.running}
        <Square class="h-4 w-4" />
        {busy ? 'Stopping...' : 'Stop PXE & HTTP Engine'}
      {:else}
        <Play class="h-4 w-4" />
        {busy ? 'Starting...' : 'Start PXE & HTTP Engine'}
      {/if}
    </button>
  </header>

  {#if actionError}
    <div
      class="flex items-start gap-3 rounded-lg border border-rose-500/40 bg-rose-950/40 p-4 text-sm text-rose-200"
    >
      <AlertCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
      <div>
        <p class="font-medium">Engine Action Failed</p>
        <p class="text-xs text-rose-300/90">{actionError}</p>
      </div>
    </div>
  {/if}

  <div class="grid gap-4 md:grid-cols-3">
    <div class="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
          PXE + HTTP Engine
        </span>
        <Server class="h-4 w-4 text-emerald-400" />
      </div>
      <div class="mt-2 flex items-center gap-2">
        <span
          class="h-2.5 w-2.5 rounded-full {$statusQuery.data?.running
            ? 'bg-emerald-400'
            : 'bg-zinc-600'}"
        ></span>
        <span class="text-lg font-semibold">
          {$statusQuery.data?.running ? 'Active' : 'Stopped'}
        </span>
      </div>
      <p class="mt-2 text-xs text-zinc-400">
        {#if $statusQuery.data?.running}
          DHCP :{$statusQuery.data.bound_dhcp_port} / :{$statusQuery.data.bound_binl_port} • TFTP :{$statusQuery
            .data.bound_tftp_port} • HTTP :{$statusQuery.data.bound_http_port}
          {$statusQuery.data.bound_https_port ? `• HTTPS :${$statusQuery.data.bound_https_port}` : ''}
        {:else}
          Click Start to bind ProxyDHCP, TFTP, and Caddy.
        {/if}
      </p>
    </div>

    <div class="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
          HTTP / TLS Sidecar
        </span>
        <Shield class="h-4 w-4 text-sky-400" />
      </div>
      <p class="mt-2 text-lg font-semibold">
        {#if $statusQuery.data?.http_mode === 'caddy_sidecar'}
          Caddy Sidecar (TLS)
        {:else if $statusQuery.data?.http_mode === 'rust_axum_fallback'}
          Rust Axum Fallback
        {:else if $statusQuery.data?.caddy_binary_found}
          Caddy Ready
        {:else}
          Axum Fallback Ready
        {/if}
      </p>
      <p class="mt-2 text-xs text-zinc-400">
        {readyImagesCount} ready Kairos netboot image(s) • Active profile:{' '}
        <span class="text-zinc-200">{defaultProfile?.name ?? 'None'}</span>
      </p>
    </div>

    <div class="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
      <div class="flex items-center justify-between">
        <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
          Container Runtime
        </span>
        <Container class="h-4 w-4 text-amber-400" />
      </div>
      <p class="mt-2 text-lg font-semibold">
        {$statusQuery.data?.container_runtime.connected
          ? `Connected (${$statusQuery.data.container_runtime.version ?? 'Podman'})`
          : 'Disconnected'}
      </p>
      <p class="mt-2 truncate text-xs text-zinc-400">
        {$statusQuery.data?.container_runtime.socket_path ?? 'Detecting socket...'}
      </p>
    </div>
  </div>

  <section class="space-y-3">
    <div class="flex items-center justify-between">
      <h3 class="text-sm font-semibold uppercase tracking-wider text-zinc-400">
        Live PXE / Caddy / Kairos Stream ({($nodesQuery.data ?? []).length} discovered nodes)
      </h3>
    </div>
    <XtermConsole
      filter="all"
      heightClass="h-80"
      banner="Negentropy Live Appliance Stream (ProxyDHCP + TFTP + Caddy + Kairos)"
    />
  </section>
</div>
