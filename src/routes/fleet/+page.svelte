<script lang="ts">
  import { createQuery, useQueryClient } from '@tanstack/svelte-query';
  import XtermConsole from '$lib/components/XtermConsole.svelte';
  import { assignNodeProfile, listNodes, listProfiles } from '$lib/api';

  const queryClient = useQueryClient();

  const nodesQuery = createQuery({
    queryKey: ['nodes'],
    queryFn: listNodes,
    refetchInterval: 2000
  });

  const profilesQuery = createQuery({
    queryKey: ['profiles'],
    queryFn: listProfiles
  });

  async function onProfileChange(mac: string, value: string) {
    await assignNodeProfile(mac, value || null);
    await queryClient.invalidateQueries({ queryKey: ['nodes'] });
  }
</script>

<div class="space-y-6">
  <header>
    <h2 class="text-2xl font-semibold tracking-tight">Target Fleet & Live Boot Monitor</h2>
    <p class="text-sm text-zinc-400">
      Track PXE-discovered machines, assign per-MAC Kairos profiles, and inspect live TFTP/HTTP boot requests.
    </p>
  </header>

  <div class="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/50">
    <table class="w-full text-left text-sm">
      <thead class="border-b border-zinc-800 bg-zinc-900 text-xs uppercase text-zinc-400">
        <tr>
          <th class="px-4 py-3">MAC Address</th>
          <th class="px-4 py-3">Architecture</th>
          <th class="px-4 py-3">Last IP</th>
          <th class="px-4 py-3">Boot Stage</th>
          <th class="px-4 py-3">Assigned Profile</th>
        </tr>
      </thead>
      <tbody class="divide-y divide-zinc-800/70">
        {#each $nodesQuery.data ?? [] as node}
          <tr class="hover:bg-zinc-900/80">
            <td class="px-4 py-3 font-mono text-xs text-emerald-300">{node.mac_address}</td>
            <td class="px-4 py-3 text-zinc-300">{node.arch}</td>
            <td class="px-4 py-3 font-mono text-xs text-zinc-400">{node.last_ip ?? '-'}</td>
            <td class="px-4 py-3">
              <span class="rounded-full bg-zinc-800 px-2.5 py-0.5 text-xs text-zinc-200">
                {node.boot_stage}
              </span>
            </td>
            <td class="px-4 py-3">
              <select
                value={node.assigned_profile_id ?? ''}
                onchange={(e) =>
                  onProfileChange(node.mac_address, (e.currentTarget as HTMLSelectElement).value)}
                class="rounded border border-zinc-700 bg-zinc-950 px-2 py-1 text-xs"
              >
                <option value="">Use Default Profile</option>
                {#each $profilesQuery.data ?? [] as prof}
                  <option value={prof.id}>{prof.name}</option>
                {/each}
              </select>
            </td>
          </tr>
        {:else}
          <tr>
            <td colspan="5" class="px-4 py-8 text-center text-sm text-zinc-500">
              No PXE clients seen yet. Start the engine and network-boot a target machine or QEMU VM.
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <section class="space-y-2">
    <h3 class="text-sm font-semibold uppercase tracking-wider text-zinc-400">
      ProxyDHCP & TFTP Traffic
    </h3>
    <XtermConsole filter="pxe" heightClass="h-64" banner="ProxyDHCP & TFTP Packet Log" />
  </section>
</div>
