<script lang="ts">
  import { createQuery, useQueryClient } from '@tanstack/svelte-query';
  import { Save, Star, Trash2, Wand2 } from 'lucide-svelte';
  import { z } from 'zod';
  import {
    defaultCloudConfig,
    deleteProfile,
    listImages,
    listProfiles,
    setDefaultProfile,
    upsertProfile
  } from '$lib/api';
  import type { BootMode } from '$lib/types';

  const queryClient = useQueryClient();

  let editingId = $state<string | null>(null);
  let name = $state('Debian 12 Auto-Install');
  let imageId = $state('');
  let bootMode = $state<BootMode>('install');
  let cloudConfigYaml = $state(
    '#cloud-config\nhostname: negentropy-node\n\ninstall:\n  auto: true\n  reboot: true\n'
  );
  let extraCmdline = $state('');
  let isDefault = $state(true);
  let errorMsg = $state<string | null>(null);

  const schema = z.object({
    name: z.string().trim().min(2, 'Profile name is required'),
    image_id: z.string().min(1, 'Select a built Kairos image'),
    cloud_config_yaml: z.string().trim().min(5, 'cloud-config YAML is required')
  });

  const imagesQuery = createQuery({
    queryKey: ['images'],
    queryFn: listImages
  });

  const profilesQuery = createQuery({
    queryKey: ['profiles'],
    queryFn: listProfiles
  });

  $effect(() => {
    if (!imageId && $imagesQuery.data?.length) {
      const ready = $imagesQuery.data.find((i) => i.status === 'ready') ?? $imagesQuery.data[0];
      if (ready) imageId = ready.id;
    }
  });

  async function loadTemplate() {
    cloudConfigYaml = await defaultCloudConfig('negentropy-deb-01');
  }

  async function saveProfile(e: SubmitEvent) {
    e.preventDefault();
    errorMsg = null;
    const payload = {
      id: editingId,
      name,
      image_id: imageId,
      boot_mode: bootMode,
      cloud_config_yaml: cloudConfigYaml,
      extra_kernel_cmdline: extraCmdline.trim() || null,
      is_default: isDefault
    };
    const check = schema.safeParse(payload);
    if (!check.success) {
      errorMsg = check.error.issues[0]?.message ?? 'Invalid profile';
      return;
    }

    try {
      await upsertProfile(payload);
      editingId = null;
      await queryClient.invalidateQueries({ queryKey: ['profiles'] });
    } catch (err) {
      errorMsg = String(err);
    }
  }
</script>

<div class="space-y-6">
  <header>
    <h2 class="text-2xl font-semibold tracking-tight">Deployment Profiles & Cloud-Init</h2>
    <p class="text-sm text-zinc-400">
      Configure Kairos declarative <code>cloud-config.yaml</code> payloads served to iPXE targets.
    </p>
  </header>

  <div class="grid gap-6 lg:grid-cols-5">
    <form
      onsubmit={saveProfile}
      class="space-y-4 rounded-xl border border-zinc-800 bg-zinc-900/60 p-5 lg:col-span-3"
    >
      <div class="flex items-center justify-between">
        <h3 class="text-base font-semibold">
          {editingId ? 'Edit Profile' : 'Create Deployment Profile'}
        </h3>
        <button
          type="button"
          onclick={loadTemplate}
          class="inline-flex items-center gap-1.5 rounded-md border border-zinc-700 px-2.5 py-1 text-xs text-zinc-300 hover:bg-zinc-800"
        >
          <Wand2 class="h-3.5 w-3.5" />
          Load Kairos Template
        </button>
      </div>

      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Profile Name</span>
          <input
            bind:value={name}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          />
        </label>

        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Kairos Image</span>
          <select
            bind:value={imageId}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          >
            <option value="">-- Select Image --</option>
            {#each $imagesQuery.data ?? [] as img}
              <option value={img.id}>{img.name} ({img.status})</option>
            {/each}
          </select>
        </label>
      </div>

      <div class="grid gap-4 sm:grid-cols-2">
        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Boot Mode</span>
          <select
            bind:value={bootMode}
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          >
            <option value="install">Install to Disk (netboot install-mode)</option>
            <option value="live">Live in RAM (netboot)</option>
          </select>
        </label>

        <label class="block space-y-1 text-sm">
          <span class="text-zinc-300">Extra Kernel Cmdline</span>
          <input
            bind:value={extraCmdline}
            placeholder="quiet"
            class="w-full rounded-md border border-zinc-700 bg-zinc-950 px-3 py-2 text-sm focus:border-emerald-500 focus:outline-none"
          />
        </label>
      </div>

      <label class="block space-y-1 text-sm">
        <span class="text-zinc-300">cloud-config.yaml</span>
        <textarea
          bind:value={cloudConfigYaml}
          rows="12"
          class="w-full rounded-md border border-zinc-700 bg-zinc-950 p-3 font-mono text-xs text-emerald-200 focus:border-emerald-500 focus:outline-none"
        ></textarea>
      </label>

      <label class="flex items-center gap-2 text-sm text-zinc-300">
        <input type="checkbox" bind:checked={isDefault} class="rounded border-zinc-700" />
        Set as default profile for unknown PXE MAC addresses
      </label>

      {#if errorMsg}
        <p class="text-xs text-rose-400">{errorMsg}</p>
      {/if}

      <button
        type="submit"
        class="inline-flex items-center gap-2 rounded-lg bg-emerald-600 px-4 py-2 text-sm font-semibold text-white hover:bg-emerald-500"
      >
        <Save class="h-4 w-4" />
        Save Deployment Profile
      </button>
    </form>

    <div class="space-y-3 lg:col-span-2">
      <h3 class="text-base font-semibold">Saved Profiles</h3>
      {#each $profilesQuery.data ?? [] as prof}
        <div class="rounded-xl border border-zinc-800 bg-zinc-900/60 p-4">
          <div class="flex items-start justify-between gap-2">
            <div>
              <div class="flex items-center gap-2">
                <span class="font-medium">{prof.name}</span>
                {#if prof.is_default}
                  <span
                    class="rounded bg-emerald-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300"
                  >
                    DEFAULT
                  </span>
                {/if}
              </div>
              <p class="mt-1 text-xs text-zinc-400">
                Mode: {prof.boot_mode} • Image {prof.image_id.slice(0, 8)}
              </p>
            </div>
            <div class="flex items-center gap-1">
              <button
                onclick={() =>
                  setDefaultProfile(prof.id).then(() =>
                    queryClient.invalidateQueries({ queryKey: ['profiles'] })
                  )}
                class="rounded p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-amber-400"
                title="Set default"
              >
                <Star class="h-4 w-4" />
              </button>
              <button
                onclick={() =>
                  deleteProfile(prof.id).then(() =>
                    queryClient.invalidateQueries({ queryKey: ['profiles'] })
                  )}
                class="rounded p-1.5 text-zinc-400 hover:bg-zinc-800 hover:text-rose-400"
                title="Delete profile"
              >
                <Trash2 class="h-4 w-4" />
              </button>
            </div>
          </div>
        </div>
      {:else}
        <div class="rounded-xl border border-dashed border-zinc-800 p-6 text-center text-sm text-zinc-500">
          No deployment profiles saved yet.
        </div>
      {/each}
    </div>
  </div>
</div>
