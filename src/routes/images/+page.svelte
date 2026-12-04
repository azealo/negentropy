<script lang="ts">
  import { createQuery, useQueryClient } from '@tanstack/svelte-query';
  import { Hammer, Trash2, CheckCircle2, Loader2, XCircle } from 'lucide-svelte';
  import { z } from 'zod';
  import XtermConsole from '$lib/components/XtermConsole.svelte';
  import {
    deleteImage,
    listImages,
    previewContainerfile,
    startKairosBuild
  } from '$lib/api';
  import type { CreateKairosImageRequest, DistroBase, KairosVariant } from '$lib/types';

  const queryClient = useQueryClient();

  let name = $state('Debian 12 Workstation');
  let distro = $state<DistroBase>('debian');
  let baseImage = $state('');
  let variant = $state<KairosVariant>('core');
  let packagesText = $state('htop, curl, vim');
  let extraLines = $state('');
  let containerfilePreview = $state('');
  let formError = $state<string | null>(null);
  let submitting = $state(false);

  const schema = z.object({
    name: z.string().trim().min(2, 'Image name must be at least 2 characters'),
    distro: z.enum(['debian', 'ubuntu', 'fedora', 'almalinux', 'rockylinux']),
    variant: z.enum(['core', 'standard'])
  });

  const imagesQuery = createQuery({
    queryKey: ['images'],
    queryFn: listImages,
    refetchInterval: 2500
  });

  function buildRequest(): CreateKairosImageRequest {
    const packages = packagesText
      .split(/[,\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      name,
      distro,
      base_image: baseImage.trim() || null,
      variant,
      k3s_version: null,
      packages,
      extra_containerfile_lines: extraLines.trim() || null
    };
  }

  $effect(() => {
    const req = buildRequest();
    previewContainerfile(req)
      .then((cf) => {
        containerfilePreview = cf;
      })
      .catch(() => {});
  });

  async function handleBuild(e: SubmitEvent) {
    e.preventDefault();
    formError = null;
    const req = buildRequest();
    const parsed = schema.safeParse(req);
    if (!parsed.success) {
      formError = parsed.error.issues[0]?.message ?? 'Invalid input';
      return;
    }

    submitting = true;
    try {
      await startKairosBuild(req);
      await queryClient.invalidateQueries({ queryKey: ['images'] });
    } catch (err) {
      formError = String(err);
    } finally {
      submitting = false;
    }
  }

  async function handleDelete(id: string) {
    await deleteImage(id);
    await queryClient.invalidateQueries({ queryKey: ['images'] });
  }
</script>

<div class="space-y-6">
  <header>
    <h2 class="text-2xl font-semibold tracking-tight">Linux Kairos Image Builder</h2>
    <p class="text-sm text-zinc-400">
      Build immutable Kairos OS containers via Podman and extract iPXE netboot artifacts via AuroraBoot.
    </p>
  </header>

  <div class="grid gap-6 lg:grid-cols-2">
    <form
      onsubmit={handleBuild}
      class="space-y-4 rounded-xl border border-zinc-800 bg-zinc-900/60 p-5"
    >
      <h3 class="text-base font-semibold">New Kairos Image Spec</h3>

      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Image Name</span>
          <input
            bind:value={name}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          />
        </label>

        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Base Distribution</span>
          <select
            bind:value={distro}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          >
            <option value="debian">Debian 12 (Primary Target)</option>
            <option value="ubuntu">Ubuntu 24.04</option>
            <option value="fedora">Fedora 41</option>
            <option value="almalinux">AlmaLinux 9</option>
            <option value="rockylinux">Rocky Linux 9</option>
          </select>
        </label>
      </div>

      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Base Image Override (optional)</span>
          <input
            bind:value={baseImage}
            placeholder="e.g. debian:bookworm-slim"
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          />
        </label>

        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Kairos Variant</span>
          <select
            bind:value={variant}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          >
            <option value="core">Core (Immutable Linux)</option>
            <option value="standard">Standard (with K3s)</option>
          </select>
        </label>
      </div>

      <label class="block space-y-1 text-sm">
        <span class="text-zinc-300">Extra Packages (comma or space separated)</span>
        <input
          bind:value={packagesText}
          class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
        />
      </label>

      <label class="block space-y-1 text-sm">
        <span class="text-zinc-300">Extra Containerfile Instructions</span>
        <textarea
          bind:value={extraLines}
          rows="3"
          placeholder="RUN echo 'Negentropy Managed' > /etc/motd"
          class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 font-mono text-xs focus:border-emerald-500 focus:outline-none"
        ></textarea>
      </label>

      {#if formError}
        <p class="text-xs text-rose-400">{formError}</p>
      {/if}

      <button
        type="submit"
        disabled={submitting}
        class="inline-flex items-center gap-2 rounded-lg bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-500 disabled:opacity-50"
      >
        <Hammer class="h-4 w-4" />
        {submitting ? 'Queuing Build...' : 'Build & Extract Netboot Artifacts'}
      </button>
    </form>

    <div class="space-y-2 rounded-xl border border-zinc-800 bg-zinc-900/60 p-5">
      <h3 class="text-base font-semibold">Generated Containerfile Preview</h3>
      <pre
        class="max-h-96 overflow-auto rounded-lg border border-zinc-800 bg-zinc-950 p-4 font-mono text-xs text-emerald-300/90"
      >{containerfilePreview || '# Preview will appear when connected to Tauri backend'}</pre>
    </div>
  </div>

  <section class="space-y-3">
    <h3 class="text-base font-semibold">Built Kairos Images</h3>
    <div class="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/50">
      <table class="w-full text-left text-sm">
        <thead class="border-b border-zinc-800 bg-zinc-900 text-xs uppercase text-zinc-400">
          <tr>
            <th class="px-4 py-3">Name</th>
            <th class="px-4 py-3">Base</th>
            <th class="px-4 py-3">Status</th>
            <th class="px-4 py-3">OCI Reference</th>
            <th class="px-4 py-3 text-right">Actions</th>
          </tr>
        </thead>
        <tbody class="divide-y divide-zinc-800/70">
          {#each $imagesQuery.data ?? [] as img}
            <tr class="hover:bg-zinc-900/80">
              <td class="px-4 py-3 font-medium">{img.name}</td>
              <td class="px-4 py-3 text-zinc-400">{img.base_image} ({img.variant})</td>
              <td class="px-4 py-3">
                <span class="inline-flex items-center gap-1.5 text-xs font-medium">
                  {#if img.status === 'ready'}
                    <CheckCircle2 class="h-4 w-4 text-emerald-400" />
                    <span class="text-emerald-300">Ready</span>
                  {:else if img.status === 'failed'}
                    <XCircle class="h-4 w-4 text-rose-400" />
                    <span class="text-rose-300" title={img.error_message ?? ''}>Failed</span>
                  {:else}
                    <Loader2 class="h-4 w-4 animate-spin text-amber-400" />
                    <span class="text-amber-300">{img.status}</span>
                  {/if}
                </span>
              </td>
              <td class="px-4 py-3 font-mono text-xs text-zinc-400">{img.oci_ref}</td>
              <td class="px-4 py-3 text-right">
                <button
                  onclick={() => handleDelete(img.id)}
                  class="rounded p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-rose-400"
                  title="Delete image"
                >
                  <Trash2 class="h-4 w-4" />
                </button>
              </td>
            </tr>
          {:else}
            <tr>
              <td colspan="5" class="px-4 py-8 text-center text-sm text-zinc-500">
                No Kairos images built yet. Create your first Debian 12 image above.
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  <section class="space-y-2">
    <h3 class="text-sm font-semibold uppercase tracking-wider text-zinc-400">
      Podman & AuroraBoot Build Logs
    </h3>
    <XtermConsole filter="build" heightClass="h-64" banner="Kairos Build Pipeline Output" />
  </section>
</div>
