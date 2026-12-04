import { isTauriEnv, subscribeTelemetry } from './api';
import type { TelemetryEvent } from './types';

export interface FormattedLogLine {
  id: number;
  category: 'build' | 'pxe' | 'http' | 'sidecar';
  text: string;
}

class TelemetryStore {
  lines = $state<FormattedLogLine[]>([]);
  private nextId = 1;
  private initialized = false;
  private listeners = new Set<(line: FormattedLogLine) => void>();

  async init() {
    if (this.initialized || !isTauriEnv()) return;
    this.initialized = true;
    try {
      await subscribeTelemetry((evt) => this.pushEvent(evt));
    } catch (err) {
      this.append('sidecar', `\x1b[31m[telemetry]\x1b[0m Failed to subscribe: ${String(err)}`);
    }
  }

  onLine(cb: (line: FormattedLogLine) => void): () => void {
    this.listeners.add(cb);
    return () => this.listeners.delete(cb);
  }

  private append(category: FormattedLogLine['category'], text: string) {
    const entry: FormattedLogLine = { id: this.nextId++, category, text };
    this.lines = [...this.lines.slice(-499), entry];
    for (const cb of this.listeners) {
      cb(entry);
    }
  }

  pushEvent(evt: TelemetryEvent) {
    const ts = new Date(evt.timestamp).toLocaleTimeString();
    switch (evt.kind) {
      case 'build_log':
        this.append(
          'build',
          `\x1b[90m${ts}\x1b[0m \x1b[36m[kairos:${evt.stream}]\x1b[0m ${evt.line}`
        );
        break;
      case 'image_status_changed':
        this.append(
          'build',
          `\x1b[90m${ts}\x1b[0m \x1b[35m[image:${evt.image_id.slice(0, 8)}]\x1b[0m status => ${evt.status}${evt.error ? ` (${evt.error})` : ''}`
        );
        break;
      case 'pxe_packet':
        this.append(
          'pxe',
          `\x1b[90m${ts}\x1b[0m \x1b[32m[ProxyDHCP]\x1b[0m ${evt.mac_address} (${evt.arch}) ${evt.message_type} -> ${evt.action}`
        );
        break;
      case 'tftp_transfer':
        this.append(
          'pxe',
          `\x1b[90m${ts}\x1b[0m \x1b[33m[TFTP]\x1b[0m ${evt.peer} fetched ${evt.filename} (${evt.bytes_sent} bytes)`
        );
        break;
      case 'http_boot_request':
        this.append(
          'http',
          `\x1b[90m${ts}\x1b[0m \x1b[34m[HTTP ${evt.status}]\x1b[0m ${evt.peer} ${evt.path} ${evt.detail}`
        );
        break;
      case 'sidecar_log':
        this.append(
          'sidecar',
          `\x1b[90m${ts}\x1b[0m \x1b[95m[${evt.source}:${evt.level}]\x1b[0m ${evt.line}`
        );
        break;
    }
  }
}

export const telemetryStore = new TelemetryStore();
