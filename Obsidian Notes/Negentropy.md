**Negentropy** is an open-source, AGPL-licensed Unified Endpoint Management (UEM) and fleet deployment platform designed to eliminate manual "USB-drive imaging" for small organizations, schools, call centers, and IT administrators.

### Executive Overview & Mission

Traditional enterprise fleet tools (like Microsoft Intune or SCCM) are overly complex and expensive, while legacy disk-cloning solutions (like FOG) rely on heavy, outdated monolithic images. Negentropy bridges this gap by offering lightweight, declarative OS image creation, zero-touch network deployment, atomic updates, and cross-platform fleet management—without requiring dedicated server hardware or network infrastructure changes.

### Licensing & Commercial Strategy

- **License:** GNU Affero General Public License v3 (AGPLv3) for full code transparency and copyleft protection.

- **Self-Hosted:** Small organizations can download the native desktop app or self-host the cloud control plane locally at zero license cost.

- **Commercial SaaS & Enterprise:** A paid, managed cloud service providing zero-infrastructure remote fleet management, centralized S3 image hosting, global WAN deployment, pre-configured image creation/maintenance services, and 24/7 dedicated support.

### 1. Deployment Frontends

- **Local Native Appliance:** A lightweight native desktop application built with Rust, Tauri (v2), and Svelte. It runs completely offline on an admin's workstation, turning it into a plug-and-play local deployment appliance via an embedded async ProxyDHCP engine (UDP ports 67/4011), lightweight TFTP server for iPXE chain-loading, managed Caddy HTTP/HTTPS sidecar, local OCI container registry endpoint, and LAN software cache.

- **Cloud Web Console:** A web-based SaaS management platform built on Rust (Axum/Actix-Web), Svelte, PostgreSQL, Caddy, and S3-compatible cloud storage. It allows administrators to build OS images in the cloud, push configuration policies, issue APNs push notifications, and manage remote fleets across disparate physical networks via secure WebSockets.


### 2. OS Image Creation & Management Engines

#### Linux Engine (Kairos Framework)

- **Architecture:** Uses the open-source Kairos meta-distribution framework to construct immutable, container-based Linux OS images (`bootc` model) from standard base distros (**Debian, Ubuntu, Fedora, AlmaLinux, Rocky Linux**).

- **Capabilities:** System directories (`/usr`, `/bin`) are read-only. Updates are delivered atomically via OCI container layer updates with automatic A/B rollback protection on failure. System parameters, users, and branding are injected at boot via declarative `cloud-init` manifests.


#### Windows Engine (Polymer Image Creator & Maxwell Daemon)

- **Polymer Creator:** A cross-platform Rust engine that orchestrates `wimlib`, `libhivex` (`hivex` crate bindings), and `xorriso` via asynchronous sub-processes (`tokio::process`) to mount, inject drivers, edit offline registry hives, apply group policies, and generate custom ISOs/WIMs dynamically across Windows, Linux, and macOS host environments.

- **Maxwell Daemon:** A background Windows System Service written in Rust (`windows-service` crate) pre-installed on client machines. It enforces post-install configurations, manages silent software updates via `winget`, `scoop`, and `chocolatey`, handles branding changes, polls master configurations, and participates in local peer-to-peer network mesh discovery.

  Chocolatey package manager is supported using local self-hosted repositories and a caching proxy using Sonatype Nexus 3.

#### macOS Engine (Hybrid MDM & MaxwellD Darwin for Mac)

- **Native Apple MDM Mode (Cloud/Hybrid):** Connects to Apple Business/School Manager (ABM/ASM) for zero-touch deployment via Automated Device Enrollment (ADE). Communicates through Apple Push Notification service (APNs) and Declarative Device Management (DDM) to enforce system profiles (`.mobileconfig`), FileVault encryption, PPPC privacy permissions, and local account creation during initial Setup Assistant.

- **Standalone MaxwellD Darwin (100% Offline & Free):** Operates without an Apple Developer account or cloud connectivity. Deploys a native Rust `LaunchDaemon` via local bootstrap scripts, managing system preferences via CLI utilities (`defaults`, `sysadminctl`), installing `.pkg`/`.dmg` applications, and fetching software updates from local LAN caching nodes.


### Deployment Methods & P2P Swarm Dynamics

Negentropy supports five deployment pathways:

1. **iPXE (Zero-Touch LAN Boot for Windows/Linux):** Blank target PCs boot over network Ethernet. The embedded ProxyDHCP server responds without interrupting the primary router, chain-loading `ipxe.efi` via TFTP and instructing clients to stream high-speed OS images over HTTP/HTTPS served by Caddy.

2. **Apple ADE / Zero-Touch Cloud Enrollment (macOS):** New or reset Macs automatically connect to Negentropy upon first boot, executing enrolled configuration profiles and pulling initial software payloads without manual intervention.

3. **P2P Mesh Swarm & Local Package Caching:** Active LAN devices discover peers via mDNS (`mdns-sd`), automatically electing a ProxyDHCP Leader. Kairos OCI container layers, WIM images, and macOS `.pkg` payloads are cached and seeded across local nodes, eliminating WAN bandwidth bottlenecks.

4. **Cloud WAN Streaming:** Remote endpoints pull image layers and configuration payloads directly over secure HTTPS from cloud object storage buckets.

5. **Pre-built USB & Recovery Partition:** Generates standalone bootable flash drives for air-gapped sites or creates a hidden, one-key local recovery partition on client drives for instant offline resets.