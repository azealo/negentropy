<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { QueryClient, QueryClientProvider } from '@tanstack/svelte-query';
  import {
    Activity,
    Cpu,
    FileCode2,
    HardDrive,
    Network,
    Settings,
    ShieldCheck
  } from 'lucide-svelte';
  import { telemetryStore } from '$lib/telemetry.svelte';

  let { children } = $props();

  const queryClient = new QueryClient({
    defaultOptions: {
      queries: {
        refetchOnWindowFocus: false,
        retry: 1
      }
    }
  });

  const navItems = [
    { href: '/', label: 'Appliance Control', icon: Activity },
    { href: '/images', label: 'Kairos Builder', icon: HardDrive },
    { href: '/profiles', label: 'Profiles & Cloud-Init', icon: FileCode2 },
    { href: '/fleet', label: 'Target Fleet', icon: Network },
    { href: '/settings', label: 'Settings', icon: Settings }
  ];

  onMount(() => {
    telemetryStore.init();
  });
</script>

<QueryClientProvider client={queryClient}>
  <div class="flex min-h-screen bg-zinc-950 text-zinc-100">
    <aside class="flex w-64 flex-col border-r border-zinc-800 bg-zinc-900/50">
      <div class="flex items-center gap-3 border-b border-zinc-800 px-5 py-4">
        <div
          class="flex h-9 w-9 items-center justify-center rounded-lg bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/30"
        >
          <Cpu class="h-5 w-5" />
        </div>
        <div>
          <h1 class="text-sm font-semibold tracking-wide text-zinc-100">NEGENTROPY</h1>
          <p class="text-[11px] text-zinc-400">Local iPXE + Kairos Appliance</p>
        </div>
      </div>

      <nav class="flex-1 space-y-1 p-3">
        {#each navItems as item}
          {@const active = page.url.pathname === item.href}
          <a
            href={item.href}
            class="flex items-center gap-3 rounded-md px-3 py-2 text-sm font-medium transition-colors {active
              ? 'bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/30'
              : 'text-zinc-400 hover:bg-zinc-800/70 hover:text-zinc-100'}"
          >
            <item.icon class="h-4 w-4" />
            <span>{item.label}</span>
          </a>
        {/each}
      </nav>

      <div class="border-t border-zinc-800 p-4 text-xs text-zinc-400">
        <div class="flex items-center gap-2 text-emerald-400">
          <ShieldCheck class="h-4 w-4" />
          <span class="font-medium">Caddy TLS + ProxyDHCP</span>
        </div>
        <p class="mt-1 text-[11px] text-zinc-500">AGPLv3 • Linux Kairos Priority</p>
      </div>
    </aside>

    <main class="flex-1 overflow-y-auto p-6">
      {@render children()}
    </main>
  </div>
</QueryClientProvider>
