<script lang="ts">
  import { onMount } from 'svelte';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import { WebLinksAddon } from '@xterm/addon-web-links';
  import { telemetryStore, type FormattedLogLine } from '$lib/telemetry.svelte';

  interface Props {
    filter?: FormattedLogLine['category'] | 'all';
    heightClass?: string;
    banner?: string;
  }

  let { filter = 'all', heightClass = 'h-72', banner = 'Negentropy Live Telemetry' }: Props = $props();

  let containerEl: HTMLDivElement | undefined = $state();

  onMount(() => {
    if (!containerEl) return;

    const term = new Terminal({
      convertEol: true,
      fontSize: 12,
      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
      theme: {
        background: '#09090b',
        foreground: '#e4e4e7',
        cursor: '#10b981'
      }
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    term.loadAddon(new WebLinksAddon());
    term.open(containerEl);
    fitAddon.fit();

    term.writeln(`\x1b[1;32m== ${banner} ==\x1b[0m`);

    for (const existing of telemetryStore.lines) {
      if (filter === 'all' || existing.category === filter) {
        term.writeln(existing.text);
      }
    }

    const unsub = telemetryStore.onLine((line) => {
      if (filter === 'all' || line.category === filter) {
        term.writeln(line.text);
      }
    });

    const resizeObserver = new ResizeObserver(() => {
      fitAddon.fit();
    });
    resizeObserver.observe(containerEl);

    return () => {
      unsub();
      resizeObserver.disconnect();
      term.dispose();
    };
  });
</script>

<div class="rounded-lg border border-zinc-800 bg-zinc-950 p-2">
  <div bind:this={containerEl} class="w-full {heightClass}"></div>
</div>
