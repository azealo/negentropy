Negentropy relies on a defense-in-depth security model to enforce cryptographic trust across the P2P deployment mesh, system runtimes, and multi-platform endpoint daemons.

## 1. P2P Mesh & Network Transport Security

- **Internal PKI & Mutual TLS (mTLS):** During endpoint onboarding, client nodes are issued short-lived cryptographic certificates signed by the master control plane. All mDNS discovery, peer-to-peer payload transfers, and WebSocket communications require mTLS (using `rustls`), blocking unauthorized nodes on local LANs. Caddy acts as an automated local CA and reverse proxy endpoint for local image distribution.

- **Merkle Tree Payload Verification:** All OCI layers, WIM chunks, and `.pkg` payloads are split into SHA-256 hash-indexed blocks. Client machines verify individual block hashes against a cryptographically signed manifest before writing data to disk, preventing chunk tampering or LAN cache poisoning.

- **ProxyDHCP Leader Authentication:** Elected ProxyDHCP leaders must sign their DHCP/PXE responses using fleet authority tokens. Unverified dynamic leaders are rejected by endpoints to prevent rogue DHCP attacks on local networks.


## 2. Platform-Specific Security Implementations

### Linux Security (Kairos Framework)

- **TPM 2.0 Measured Boot:** Bootloaders, kernel images, and initramfs files are measured into TPM 2.0 Platform Configuration Registers (PCRs). LUKS disk encryption keys are unsealed only when boot integrity checks pass.

- **Immutable Filesystems (`dm-verity`):** System directories (`/usr`, `/bin`) operate as read-only layers backed by kernel-level `dm-verity` hashing to instantly detect and halt unauthorized disk modifications.


### Windows Security (Polymer Engine & Maxwell Daemon)

- **WDAC & Authenticode Signing:** The `Maxwell Daemon` system service, scripts, and staging tools are signed using an Authenticode certificate. Windows Defender Application Control (WDAC) policies prevent unsigned code execution during and after deployment.

- **IPC Pipe ACLs & Service Hardening:** `Maxwell Daemon` runs as a background service using the Rust `windows-service` crate and `windows-rs` API bindings. Inter-process communication (IPC) named pipes are restricted via strict Discretionary Access Control Lists (DACLs) to prevent unprivileged local privilege escalation.

- **Code Signing Pipeline:** Open-source builds are signed via SignPath Foundation (or an Open-Source OV certificate) integrated directly into GitHub Actions, applying RFC 3161 timestamps to maintain executable trust past certificate expiration dates.


### macOS Security (MDM & MaxwellD Darwin)

- **Gatekeeper & Notarization:** All native Rust binaries, local bootstrap scripts, and LaunchDaemons are signed with Apple Developer ID certificates and submitted for Apple Notarization.

- **TCC / PPPC Profiles:** Cloud/Hybrid MDM mode pushes Privacy Preferences Policy Control (PPPC) profiles to pre-approve `MaxwellD Darwin` permissions (Full Disk Access, System Extension management) without prompting end-users.

- **Secure Enclave & System Keychain:** Client mTLS keys and authorization tokens are stored within the native macOS System Keychain protected by the hardware Secure Enclave.