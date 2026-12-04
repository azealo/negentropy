**Windows Polymer Engine & Maxwell Daemon**

- **Image & ISO Manipulation Utilities:** `std::process::Command` / `tokio::process::Command` orchestrating external native toolchains:
  - `wimlib` (`wimlib-imagex`) for mounting, applying, capturing, and modifying Windows WIM/SWM/ESD files
  - `xorriso` for generating bootable El Torito ISO images across platforms
  - `libhivex` (`hivex` crate) for offline parsing and modification of Windows registry hives (`SYSTEM`, `SOFTWARE`)

- **Low-Level Native System Interfacing:** `windows-rs` (official Microsoft Win32/COM bindings for low-level system execution, volume management, and file system calls)
- **Windows Service Control:** `windows-service` (configures and manages `Maxwell Daemon` as a native background Windows System Service)

 Linux Kairos Creator Engine

- **Container Runtime Integration:** `bollard` (pure Rust asynchronous client for the Docker/Podman daemon API) to programmatically build custom Kairos `Containerfiles`, export OCI images, and construct bootable ISO files
- **System & Process Execution:** `tokio::process` (handles asynchronous subprocess orchestration, streaming build/extract logs directly to the Svelte frontend via Tauri IPC events)