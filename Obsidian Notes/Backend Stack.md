**Native Desktop Application**

- **Desktop App Wrapper:** `tauri` (v2) / `tauri-build` (binds the asynchronous Rust backend to the Svelte frontend via type-safe IPC commands and capability permissions)

- **Embedded Database:** `sqlx` (with SQLite) or `rusqlite` (embedded, zero-CGO asynchronous/synchronous SQLite database for local application state and node metadata)

- **DHCP & ProxyDHCP Server:** Custom UDP socket server built on `tokio::net::UdpSocket` and `dhcproto` (intercepts PXE boot requests on UDP port 67/4011 without disrupting local gateway routers)

- **TFTP & HTTP Boot Engine:** 
  - **TFTP Server:** Minimal async TFTP engine built on `tokio::net::UdpSocket` (serves the initial lightweight `ipxe.efi` binary to PXE clients)
  - **HTTP/HTTPS Image Server:** `Caddy` sidecar managed via `tokio::process` and Caddy's JSON Admin API (handles high-speed static file streaming, HTTP Range requests, automatic local TLS certificates, and bandwidth throttling for multi-gigabyte WIMs, ISOs, and Kairos layers)

- **mDNS Peer Discovery:** `mdns-sd` or `astro-dnssd` (advertises and discovers local Negentropy deployment nodes on the LAN)

- **Embedded OCI Registry / Image Cache:** `oci-spec` paired with `Caddy` reverse proxy routing (runs a lightweight, embedded OCI layer distribution endpoint inside the desktop process to feed Kairos layers)


**Cloud Web Service (SaaS API)**

- **HTTP Router & Gateway:** `Caddy` (reverse proxy, automatic TLS termination, and static asset serving) paired with an `axum` or `actix-web` API engine (high-performance asynchronous REST API powered by `tokio` and `hyper`)

- **Database & ORM / Query Builder:** `sqlx` or `sea-orm` paired with `tokio-postgres` (fully asynchronous PostgreSQL driver with connection pooling and compile-time SQL verification)

- **Cloud Bucket Storage:** `aws-sdk-s3` (official AWS SDK for Rust, handling stream uploads and multi-part downloads of multi-gigabyte ISO and WIM files to S3/MinIO)

- **Authentication & Security:** `jsonwebtoken` (stateless JWT issue/validation), `argon2` / `bcrypt` (secure password hashing)

- **Real-time Fleet Control:** `tokio-tungstenite` (WebSockets) or `tonic` (gRPC) (persistent, low-latency channels connecting remote endpoints and Maxwell daemons to the control plane)