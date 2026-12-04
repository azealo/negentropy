# Negentropy

Open-source (`AGPL-3.0-or-later`) Unified Endpoint Management (UEM) and fleet deployment platform.

## Phase 1 Priority: Local Native Appliance (Rust + Tauri v2 + SvelteKit + iPXE + Linux Kairos)

### Workspace Layout

- `crates/negentropy-core`: Shared domain models, network/socket detection, and live telemetry event types.
- `crates/negentropy-db`: Embedded SQLite (`sqlx`) storage for Kairos images, deployment profiles, fleet MAC telemetry, and settings.
- `crates/negentropy-pxe`: Async ProxyDHCP (`UDP 67/4011` via `dhcproto`), RFC 2347/2348 async TFTP (`UDP 69`), and dynamic `#!ipxe` script renderer.
- `crates/negentropy-caddy`: Bundled TLS-first Caddy sidecar managed via JSON Admin API with an automatic Rust `axum` HTTP fallback.
- `crates/negentropy-kairos`: Podman/Docker image builder (`bollard`) generating multi-stage `Containerfile` templates (`Debian`, `Ubuntu`, `Fedora`, `AlmaLinux`, `RockyLinux`) via `kairos-init` and extracting iPXE netboot artifacts (`kairos-kernel`, `kairos-initrd`, `kairos.squashfs`) via AuroraBoot.
- `src-tauri`: Tauri v2 shell exposing commands and streaming channels to the UI.
- `src`: SvelteKit (`@sveltejs/adapter-static`) + Svelte 5 + Tailwind CSS + `@xterm/xterm` desktop console.

### Development (NixOS / Nix Flakes)

```bash
nix develop
pnpm install
pnpm tauri dev
```

### Real LAN Privileged Ports (`67` / `69`)

On Linux, binding DHCP (`67`) and TFTP (`69`) requires `CAP_NET_BIND_SERVICE` on the compiled binary (or configuring unprivileged test ports in **Settings**):

```bash
sudo setcap 'cap_net_bind_service=+ep' src-tauri/target/debug/negentropy-tauri
```

### Verification Commands

```bash
nix develop --command bash -c 'pnpm check && pnpm build'
nix develop --command bash -c 'cargo test --workspace'
nix develop --command bash -c 'cargo clippy --workspace --all-targets -- -D warnings'
```
